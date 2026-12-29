PARTS := $(dir $(lastword $(MAKEFILE_LIST)))
PART := $(basename $(notdir $(lastword $(MAKEFILE_LIST))))
