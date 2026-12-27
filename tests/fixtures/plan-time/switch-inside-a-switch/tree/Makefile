FAST = false
MODE = plain
ifeq ($(FAST),true)
MODE = fast
DEEP = false
ifeq ($(DEEP),true)
MODE = deep
out.txt: deep.txt
WIDE = false
ifeq ($(WIDE),true)
MODE += and wide
endif
endif
endif
out.txt:
	echo $(MODE) > $@
	echo "from $^" >> $@
deep.txt:
	echo deep > $@
