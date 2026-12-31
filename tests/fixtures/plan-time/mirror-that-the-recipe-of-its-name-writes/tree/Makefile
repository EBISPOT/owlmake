# With `MIR=false` the recipe of `mirror-z` writes the mirror itself, and leaves nothing to put in
# place. It runs in every build that needs the mirror, which is as new as it leaves it. The mirror
# `y` is made so under either value. Its rule needs the name first and no more, so a mirror that is
# there is as old to the run as it was, and what is cut from it is cut again by the next.
MIR = true
IMPORTS = y z

out.txt:
	echo old > mirror/z.owl
	touch -d '1 hour ago' mirror/z.owl
	$(MAKE) MIR=false mirror/z.owl
	$(MAKE) MIR=false all
	touch -d '2 hours ago' mirror/y.owl
	touch -d '1 hour ago' imports/y_import.owl imports/z_import.owl
	$(MAKE) MIR=false mirror-z
	$(MAKE) all
	touch -d '1 hour ago' mirror/z.owl
	touch up/z.ofn
	$(MAKE) all
	cat runs.txt imports/y_import.owl imports/z_import.owl > $@

all: imports/y_import.owl imports/z_import.owl

imports/%_import.owl: mirror/%.owl
	cp $< $@
	echo cut $@ >> runs.txt

ifeq ($(MIR),true)
mirror/z.owl: up/z.ofn
	cat $< > $@
	echo made $@ >> runs.txt
else
.PHONY: mirror-z
mirror-z:
	cat up/z.ofn > mirror/z.owl
	echo fetched z >> runs.txt
mirror/z.owl: mirror-z
endif

.PHONY: mirror-y
mirror-y:
	cat up/y.ofn > mirror/y.owl
	echo fetched y >> runs.txt
mirror/y.owl: | mirror-y
	test -f $@
