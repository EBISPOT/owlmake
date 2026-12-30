# Every run gives `X` a value: its default stops the build. So a target may be named by it.
X ?= $(error set X)
Y ?= y

all: $(X).out other.txt

$(X).out: V = its own
$(X).out: a.txt
	echo "$@ $(basename $@) $(V) $(X)" > $@

$(X).a $(X)/$(Y).b &: a.txt b.txt
	mkdir -p $(X)
	cat $^ > $(X).a
	cp b.txt $(X)/$(Y).b

other.txt: $(X).out | $(X).a
	cat $< $| > $@

.PHONY: $(X)-check
$(X)-check: $(X).a
	cp $< checked.txt

%.csv: %.out
	cp $< $@
