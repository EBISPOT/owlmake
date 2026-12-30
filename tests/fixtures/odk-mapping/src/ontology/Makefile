# What `make TARGET NAME=VALUE` gives, and the targets that are commands of their own.
WHO ?= nobody

.PHONY: prepare_release refresh-imports refresh-imports-excluding-large all_imports test

who.txt:
	echo $(WHO) > $@

prepare_release refresh-imports refresh-imports-excluding-large all_imports test:
	echo $@ $(WHO) > made.txt
