# A recipe that reads X in a run that gives it no value stops with the text. Every other builds.
X ?= $(error set X to one of $(ONES))
ONES = a b

ifeq ($(MIR),true)
SAID = on
endif

out.txt: other.txt
	mkdir -p made
	echo "$(X) $(SAID)" > $@
	cat $< >> $@

other.txt:
	echo other > $@

%.md:
	echo "$* $(X)" > $@
