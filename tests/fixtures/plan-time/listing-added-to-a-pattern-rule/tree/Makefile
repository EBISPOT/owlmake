# A rule that gives a target the files of a folder and no recipe leaves its recipe
# to the pattern rule that makes it, which has them after its own.
PARTS = $(wildcard parts/*.txt)

all.list: $(PARTS)
%.list:
	cat $^ > $@

# The pattern rule needs a file of its own, which the listing may name too.
after.cat: $(wildcard parts/*.txt)
%.cat: src/a.src
	cat $^ > $@
made/a.res: $(PARTS)
made/%.res: parts/%.txt
	mkdir -p made && cat $^ > $@
both.sum: $(PARTS)
%.sum: $(PARTS)
	cat $^ > $@

# The listing beside another file, after one, and in a second rule.
beside.cat: src/b.src $(PARTS)
joined.cat: $(PARTS)
joined.cat: src/c.src

# The first of the files, names made from them, and files that only come first.
first.copy: $(PARTS)
%.copy:
	cp $< $@
mids.list: $(patsubst parts/%.txt,%.mid,$(PARTS))
%.mid: parts/%.txt
	sed s/part/mid/ $< > $@
ordered.list: src/a.src | $(PARTS)

# The pattern rule the files there are call for is the second: one that needs
# another file, a file the listing names, none, or the listing itself.
second.way: $(PARTS)
%.way: %.one
	cat $^ > $@
%.way: %.two
	cp $< $@
second.pick: $(PARTS)
%.pick: %.one
	cat $^ > $@
%.pick: parts/c.txt
	cp $< $@
second.mark: $(PARTS)
%.mark: %.one
	cat $^ > $@
%.mark:
	echo made > $@
second.half: $(PARTS)
%.half: %.one
	cat $^ > $@
%.half: $(PARTS)
	cp $< $@

# No file.
none.done: $(wildcard none/*.txt)
%.done:
	echo "made of [$^]" > $@
