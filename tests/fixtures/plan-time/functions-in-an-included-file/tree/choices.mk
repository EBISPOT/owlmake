CHOSEN := $(if $(shell cat flag.txt),$(shell cat words.txt),none)
LAZY = $(if $(shell cat flag.txt),full,empty)$(and $(shell cat flag.txt),!)
LISTED = $(foreach file,$(wildcard data/*.txt),$(basename $(notdir $(file))))
