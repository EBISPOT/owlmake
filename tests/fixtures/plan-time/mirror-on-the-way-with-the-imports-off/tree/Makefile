# The one rule that names the mirror stands under the switch of the imports. With that off
# the mirror is a file on the way to `out.txt`, and goes once that is made.
MIR = true
IMP = true
IMPORTS = a

all: out.txt

%.txt: mirror/%.owl
	cat $< > $@
	echo made $@ >> runs.txt

mirror/%.owl: %.source
	cat $< > $@
	echo made $@ >> runs.txt

ifeq ($(IMP),true)
imports/out_import.owl: mirror/out.owl
	cat $< > $@
	echo made $@ >> runs.txt
endif
