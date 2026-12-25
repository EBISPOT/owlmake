PAT ?= false
out.txt: x.txt
	cat $< > $@
	echo $(PAT) >> $@
ifeq ($(PAT),true)
x.txt:
	echo on > $@
else
x.txt:
	echo off > $@
endif
