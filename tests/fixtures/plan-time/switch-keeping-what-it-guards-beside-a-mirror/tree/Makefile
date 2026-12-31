IMP = true
MIR = true

all: out.txt imports/local-a.txt

out.txt: made.txt
	cat $< > $@

ifeq ($(MIR),true)
mirror/a.txt: upstream.txt
	mkdir -p mirror
	cp $< $@
endif

# Made from a mirror by a rule that `IMP` does not guard, so made whatever `IMP` is.
imports/local-a.txt: mirror/a.txt
	mkdir -p imports
	cp $< $@

ifeq ($(IMP),true)
made.txt: in.txt
	cp $< $@
endif
