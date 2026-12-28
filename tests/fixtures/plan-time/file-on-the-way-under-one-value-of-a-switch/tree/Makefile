# Each part has a stamp that pattern rules make, and that a rule of the part's own names
# under one value of a switch, or of two. Under any other a stamp that is missing is a file
# on the way to the part, and no reason to make the part again.
DOWNLOADS = true
CHECKED = false
SIGNED = false

out.txt: parts/a.txt parts/b.txt parts/c.txt parts/d.txt
	cat $^ > $@

parts/%.txt: stamps/%.txt
	echo "$* was made from its stamp" >> $@

stamps/%.txt: | stamps
	touch $@

stamps:
	mkdir -p $@

.PRECIOUS: parts/%.txt stamps/%.txt

ifeq ($(DOWNLOADS),true)
parts/a.txt: a.src stamps/a.txt
	cp a.src $@
endif

ifeq ($(CHECKED),true)
parts/b.txt: b.src stamps/b.txt
	cp b.src $@
endif

ifeq ($(CHECKED),true)
ifeq ($(SIGNED),true)
parts/d.txt: d.src stamps/d.txt
	cp d.src $@
endif
endif
