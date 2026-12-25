X = false

all: out.txt

ifeq ($(X),true)
# What it is made from is known only to a command.
extra.txt: $(shell cat list.txt; true)
	cat $^ > $@
else
kept.txt: in.txt
	cp $< $@
endif

out.txt: in.txt
	cp $< $@
