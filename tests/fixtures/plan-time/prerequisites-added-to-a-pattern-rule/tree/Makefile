# A rule that gives a target prerequisites and no recipe leaves its recipe to the
# pattern rule that makes it, which then has them after its own.
all: a.txt b.txt none.txt empty.txt said.txt r.res s.res t.res p.sum s.sum t.sum k.end c.cat lists
	ls *.txt *.res *.sum *.end *.cat *.out made > out.log
.PHONY: all said.txt lists

%.txt: src/%.txt
	echo "$@ from $< of $^" > $@ && cat $< >> $@
a.txt: extra.txt
a.txt: | made
made:
	mkdir made && touch made/dir

# What it adds may be what the pattern rule needs already.
b.txt: extra.txt src/b.txt

# No file for the pattern rule to make it from: it has a rule all the same, with
# nothing to run.
none.txt: extra.txt

# An empty recipe is a recipe, and a phony name is made by no pattern rule.
empty.txt: src/k.txt ;
said.txt: src/k.txt

# Two rules for one pattern: the one its files are there for makes it. By the time
# the build runs, `s.one` is there too, and there is nothing for `t.res`.
%.res: %.one
	echo "one $*" > $@ && cat $< >> $@
%.res: %.two
	echo "two $*" > $@ && cat $< >> $@
r.res s.res t.res: extra.txt

# And two that read all there is to need: `p.one` is there for the first, `s.one` by
# then too, and nothing for either to make `t.sum` from.
%.sum: %.one
	cat $^ > $@
%.sum: %.three
	cat $^ $^ > $@
p.sum s.sum t.sum: extra.txt

# What the pattern rule needs is another's to make.
%.end: made/%.mid
	cp $< $@
made/%.mid: src/%.txt | made
	cp $< $@
k.end: extra.txt

# The pattern rule needs nothing of its own.
%.cat:
	cat $^ > $@
c.cat: src/b.txt extra.txt

# One target for each file of a folder.
%.out: list/%.in
	cat $^ > $@
LISTS = $(patsubst list/%.in,%.out,$(wildcard list/*.in))
lists: $(LISTS)
$(LISTS): extra.txt
