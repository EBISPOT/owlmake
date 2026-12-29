# The names a generated Makefile has targets about itself under, in one a person wrote.
# `help` stands first, so a run that names no target makes it.
.PHONY: help
help: config_check update_repo
	@echo "$$data" > help.txt

define data
Usage: make TARGET
* out.txt:	the only file there is to make
endef
export data

config_check:
	@echo checked > $@.txt

update_repo: odkversion
	@echo updated > $@.txt

odkversion:
	@echo none > $@.txt

out.txt:
	echo out > $@
