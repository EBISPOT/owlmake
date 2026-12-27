# A switch of the standard build, tested by a rule of the repository, which imports nothing.
ifeq ($(IMP),true)
extra.txt:
	echo extra > $@
endif
other.txt:
	echo other > $@
