# The version is made of the day, and so is what is made of either as it is read.
TODAY ?= $(shell date +%Y-%m-%d)
VERSION := v$(TODAY)
FOLDER := releases/$(VERSION)
STAMP := on-$(TODAY)

out.txt:
	echo "$(FOLDER) $(STAMP)" > $@
