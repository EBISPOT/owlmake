# What a run is told as it starts, beside the standard build: in every run, where it names
# VERBOSE, and under either value of IMP.
$(info own words)
ifeq ($(VERBOSE),1)
$(info verbose: $(shell echo v))
endif
ifeq ($(IMP),true)
$(info imports on)
else
$(info imports off)
endif

x.txt:
	echo x > $@
