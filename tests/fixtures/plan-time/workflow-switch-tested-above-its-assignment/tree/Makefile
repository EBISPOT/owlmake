ifeq ($(IMP),true)
imp.txt:
	echo on > $@
else
imp.txt:
	echo off > $@
endif
IMP = false
out.txt: imp.txt
	echo "$(IMP)" | cat $< - > $@
