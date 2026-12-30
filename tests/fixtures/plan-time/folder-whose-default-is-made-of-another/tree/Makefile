# The folder a rule reads a file from is a run's to name, and its default is made of another
# variable that a run may name as well.
BASE ?= data
RES ?= $(BASE)
all: out.txt k.res x.txt
out.txt: $(RES)/a.txt
	cat $< > $@
%.res: $(RES)/a.txt
	echo $(notdir $^) $(RES) > $@
x.txt:
	echo $(RES) $(BASE) > $@
