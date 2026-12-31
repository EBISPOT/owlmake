# With `MIR=false` the mirror needs `mirror-z`, a phony name that no rule makes: there is nothing to
# do for it and nothing for the mirror, and the module goes by the age of that.
MIR = true
IMPORTS = z

out.txt:
	echo old > mirror/z.owl
	$(MAKE) MIR=false mirror/z.owl
	$(MAKE) MIR=false all
	echo again >> runs.txt
	$(MAKE) MIR=false all
	touch -d '1 hour ago' mirror/z.owl
	touch up/z.ofn
	$(MAKE) all
	cat runs.txt imports/z_import.owl > $@

all: imports/z_import.owl

imports/z_import.owl: mirror/z.owl
	cp $< $@
	echo cut >> runs.txt

ifeq ($(MIR),true)
mirror/z.owl: up/z.ofn
	cat $< > $@
	echo made $@ >> runs.txt
else
.PHONY: mirror-z
mirror/z.owl: mirror-z
endif
