# Three switches have a default, and the last two none. The mirror is one of what
# owlmake makes with an engine of its own where a rule says how.
IMP ?= true
MIR ?= false
IMP_LARGE ?= true
ifeq ($(IMP),true)
MODULES = cut.txt
cut.txt:
	echo "modules cut: $(IMP)" > $@
else
MODULES = kept.txt
kept.txt:
	echo "modules kept: $(IMP)" > $@
endif
ifeq ($(MIR),true)
mir.txt:
	echo "mirrors fetched" > $@
else
mir.txt:
	echo "mirrors kept" > $@
endif
ifeq ($(IMP_LARGE),true)
imp-large.txt:
	echo "large imports" > $@
else
imp-large.txt:
	echo "no large imports" > $@
endif
ifeq ($(PAT),true)
pat.txt:
	echo "patterns" > $@
else
pat.txt:
	echo "no patterns" > $@
endif
ifeq ($(COMP),true)
comp.txt:
	echo "components" > $@
else
comp.txt:
	echo "no components" > $@
endif
out.txt: $(MODULES) mir.txt imp-large.txt pat.txt comp.txt
	cat $^ > $@
	echo "in the environment: [$$IMP] [$$MIR]" >> $@
mirror/source.txt:
	mkdir -p mirror
	echo "a mirror" > $@
