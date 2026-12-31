# What a mirror's rule needs is there before its recipe runs, order-only or not: a
# directory, a file another rule makes, what a phony target writes. Where something
# is not there and nothing makes it, the mirror fails for want of it.
MIR = true
IMPORTS = a b c d

out.txt: imports/a_import.owl imports/b_import.owl imports/d_import.owl
	cat $^ > $@
	$(MAKE) mirror/c.owl; echo "mirror/c.owl: $$?" >> $@
	$(MAKE) mirror/a.owl; echo "mirror/a.owl: $$?" >> $@

imports/%_import.owl: mirror/%.owl
	mkdir -p imports && cp $< $@

ifeq ($(MIR),true)
.PHONY: mirror-a mirror-b mirror-c prep
mirror-a: | tmp
	cp a.ofn tmp/mirror-a.owl
mirror/a.owl: mirror-a | mirror
	cp tmp/mirror-a.owl $@
mirror-b: made.ofn prep | tmp
	cp made.ofn tmp/mirror-b.owl
mirror/b.owl: mirror-b | mirror
	cp tmp/mirror-b.owl $@
mirror-c: | nowhere
	cp a.ofn tmp/mirror-c.owl
mirror/c.owl: mirror-c
	cp tmp/mirror-c.owl $@
mirror/d.owl: a.ofn | cache
	cp a.ofn cache/d.owl && cp cache/d.owl $@
endif

made.ofn: a.ofn
	sed s/one/made/ $< > $@

prep: | logs
	echo prep > logs/prep.txt

tmp mirror logs cache:
	mkdir -p $@
