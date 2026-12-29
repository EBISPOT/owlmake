SELF := $(abspath $(lastword $(MAKEFILE_LIST)))
ROOT := $(dir $(SELF))
IMP = true
include parts/one.mk
ifeq ($(IMP),true)
include parts/two.mk
endif
ifneq (,$(findstring one.mk,$(MAKEFILE_LIST)))
SEEN = one
endif

out.txt: $(PART).txt read.txt ## Everything
	cat $(ROOT)a.txt $(ROOT)$(PARTS)b.txt $^ > $@
read.txt:
	echo "$(notdir $(SELF)) reads $(words $(MAKEFILE_LIST)): $(MAKEFILE_LIST) ($(SEEN))" > $@
	echo "$(foreach file,$(sort $(MAKEFILE_LIST)),<$(notdir $(file))>)" >> $@
$(PART).txt:
	echo $@ > $@
help: ## Print this
	@grep -hE '^[a-z.]+:.*## ' $(MAKEFILE_LIST) | sort
count: ## Count the lines
	echo $(shell cat $(firstword $(MAKEFILE_LIST)) | wc -l) > $@
