# A conditional compares the value as it is, the blank before a comment included, unless
# it strips it. A recipe's shell reads no blank there.
MIR = true # whether to mirror
MODE = fast # how to build
EMPTY =
NONE = $(EMPTY) # one blank
OF_ONE = $(MODE)
TOLD =
ifeq ($(MIR),true)
MIRRORED = as true
else
MIRRORED = not as true
endif
ifeq ($(strip $(MIR)),true)
STRIPPED = as true
else
STRIPPED = not as true
endif
ifeq ($(MODE),fast )
TOLD += its blank is read
endif
ifneq "$(OF_ONE)" "fast"
TOLD += that of what it is made of is too
endif
ifdef NONE
TOLD += one blank is a value
endif
ifneq ($(NONE),)
TOLD += and not nothing
endif
ifdef EMPTY
TOLD += no text is a value
endif
out.txt: $(if $(NONE),kept.txt)
	echo "$(MIRRORED), $(STRIPPED)" > $@
	echo "$(TOLD)" >> $@
	if [ $(MIR) = true ]; then echo "true to a shell" >> $@; fi
kept.txt:
	echo kept > $@
