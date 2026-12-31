# A run that names no target makes what the first one needs, in the order its rules name it. The
# module needs its mirror, then `t.txt`, which needs a name that `IMP=false` takes the rule of: the
# mirror is made, and the build fails for want of the name.
IMP = false
IMPORTS = a

.PHONY: all
all: imports/a_import.owl

ifeq ($(IMP),true)
n:
.PHONY: n
endif

imports/a_import.owl: mirror/a.owl t.txt
	cp mirror/a.owl $@
	echo made $@ >> runs.txt
mirror/a.owl: up/a.ofn
	cp $< $@
	echo made $@ >> runs.txt
t.txt: n
	echo t > $@

out.txt:
	$(MAKE) || echo failed >> runs.txt
	$(MAKE) IMP=true
	cat runs.txt imports/a_import.owl > $@
