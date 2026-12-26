ifeq ($(IMP),true)
imp.txt:
	echo on > $@
else
imp.txt:
	echo off > $@
endif
IMP ?= true
out.txt: imp.txt
	echo "$(IMP)" | cat $< - > $@
mirror/source.txt:
	mkdir -p mirror
	echo "a mirror" > $@
