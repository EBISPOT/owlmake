FAST = false
DEEP = false
WIDE = false
MODE = plain
ifeq ($(FAST),true)
ifeq ($(DEEP),false)
MODE = other
endif
# Below the one on DEEP, so what DEEP changes shows only where WIDE is on too.
ifeq ($(WIDE),false)
MODE = deep
endif
endif
out.txt:
	echo $(MODE) > $@
