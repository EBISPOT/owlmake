all: sub/diffr-x.txt sub/chain-x.txt sub/chain-x sub/note-a.txt lib/foo.txt a-b.txt a.res b.res sub/c.res z.cls d.rep
	cat $^ > out.txt

# A pattern with no slash is one for names in every folder: the folder stands
# in front of what the rule needs by its `%`, and in `$*`.
diffr-%.txt: base-%.src common.src
	echo "$* $@ $< $^" > $@

# What this one needs is another pattern rule's to make, so `%.txt` below, which
# needs nothing, makes the names it fits.
chain-%.txt: link-%.src
	echo "$* $@ $<" > $@
link-%.src:
	echo "link $*" > $@
chain-%: link-%.src
	echo "$* $@ $<" > $@

# sub/note-a.txt is a file of the repository: what this rule needs is not there.
note-%.txt: raw-%.txt
	cat $< > $@

# The shortest stem, whichever rule comes first.
%.txt:
	echo "any $*" > $@
lib/%.txt:
	echo "lib $*" > $@

# Of stems of one length, the rule that is defined first.
a-%.txt:
	echo "opens $*" > $@
%-b.txt:
	echo "closes $*" > $@

# Two rules for one pattern: the first whose prerequisites are there.
%.res: %.one
	echo "one $*" > $@
%.res: %.two
	echo "two $*" > $@
sub/c.two:
	echo two > $@

# The same rule again takes the place of the one before it.
%.cls: common.src
	echo "before $*" > $@
%.cls: common.src
	echo "after $*" > $@

# One for the same pattern that needs more than the first is never used.
%.rep: common.src
	echo "first $*" > $@
%.rep: common.src a.one
	echo "second $*" > $@
