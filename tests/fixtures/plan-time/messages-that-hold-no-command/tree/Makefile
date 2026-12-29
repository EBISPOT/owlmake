# Each is printed as a build starts, wherever its line stands, and once.
WHO ?= nobody
V = 3
FAST = true
LISTED := $(wildcard *.a)
HELLO = $(info hello from a variable)

$(info plain text, with a comma)
$(info  two  blanks  )
$(info for $(WHO), v is $(V), unset is <$(UNSET)>)
$(info files: $(LISTED), and again $(wildcard *.a))
$(HELLO)
$(info one)$(info two on a line)
$(if $(UNSET),$(info it is set),$(info it is not set))
$(if $(V),$(warning careful of $(V)))
ifeq ($(FAST),true)
$(info fast)
else
$(info slow)
endif
$(info read from: $(notdir $(MAKEFILE_LIST)))

out.txt: f.a
	cat f.a > $@
