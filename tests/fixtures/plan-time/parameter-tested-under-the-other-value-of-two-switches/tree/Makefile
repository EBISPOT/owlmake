FAST = false
DEEP = false
X ?= z

ifeq ($(FAST),true)
all: fast.txt out.txt
ifeq ($(X),a)
all: more.txt
endif
else
all: out.txt
endif

ifeq ($(FAST),true)
ifeq ($(X),a)
out.txt: b.txt

only.txt: b.txt
	echo only $(X) $^ > $@
endif
endif

ifeq ($(DEEP),true)
ifeq ($(X),a)
out.txt: c.txt
endif
endif

out.txt:
	echo $(X) $^ > $@

fast.txt more.txt b.txt c.txt:
	echo $@ > $@
