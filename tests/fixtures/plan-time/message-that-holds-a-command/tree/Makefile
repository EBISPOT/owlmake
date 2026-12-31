# A message is printed as a build starts, and a command in it runs then, once.
FAST = true
WHO ?= nobody

$(info for $(WHO): $(shell echo read >> log.txt; wc -l < f.a) line)
$(warning a warning with $(shell echo warned >> log.txt; echo something) in it)
ifeq ($(FAST),true)
$(info fast $(shell echo fast >> log.txt))
else
$(info slow $(shell echo slow >> log.txt))
endif

out.txt: f.a
	cat f.a log.txt > $@
