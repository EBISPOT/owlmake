QUICK = true
KEEP = true
SLOW = yes
FINE = false
HELD = true
BOTH = true
TESTED = true
QUICK_OF = none

.PHONY: all
all: quick.txt keep.txt slow.txt fine.txt held.txt both.txt tested.txt guarded.txt inner.txt

ifeq ($(strip $(QUICK)),true)
QUICK_OF = a.txt
quick.txt: a.txt
	echo quick > $@
else
quick.txt:
	echo not quick, $(QUICK_OF) > $@
endif

ifneq ($(KEEP),false)
keep.txt:
	echo keep > $@
else
keep.txt:
	echo drop > $@
endif

# What stands under a word it does not have is no rule of the build.
ifeq "$(SLOW)" "true"
only.txt:
	echo only while slow > $@
slow.txt:
	echo slow > $@
else
slow.txt:
	echo not slow > $@
endif

ifeq ($(FINE),on)
fine.txt:
	echo fine > $@
else
fine.txt:
	echo not fine > $@
endif

ifeq ($(HELD),true)
held.txt:
	echo on, $(HELD) > $@
else
held.txt:
	echo off, $(HELD) > $@
endif

both.txt:
ifeq ($(BOTH),true)
	echo true > $@
endif
ifeq ($(BOTH),false)
	echo false > $@
endif

# A test of the shell compares the switch as well, and holds none of its text.
tested.txt: a.txt
	if [ $(TESTED) = true ] && [ -f a.txt ]; then cp $< $@; else echo not tested > $@; fi
ifeq ($(TESTED),true)
guarded.txt:
	echo on > $@
else
guarded.txt:
	echo off > $@
endif

inner.txt:
	$(MAKE) quick.txt keep.txt slow.txt QUICK=1 KEEP=0 SLOW=TRUE -B
	cat quick.txt keep.txt slow.txt > $@
	$(MAKE) quick.txt keep.txt slow.txt QUICK=true KEEP=false SLOW=true -B
	cat quick.txt keep.txt slow.txt >> $@
	$(MAKE) quick.txt keep.txt slow.txt -B
