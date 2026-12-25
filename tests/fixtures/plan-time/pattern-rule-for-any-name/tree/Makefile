# A rule for `%` fits every name there is. It makes a file from the `.gen` beside
# it, a source file has none, and nothing is made by it on the way to another name.
.PHONY: all
all: source.txt.copy sub/source.txt.copy made.txt second.txt more.txt kept.out chosen.out

# Files of the repository, which the rule fits and does not make.
source.txt.copy: source.txt
	cat $< > $@
sub/source.txt.copy: sub/source.txt
	cat $< > $@

# Named here, not there, and with something to make them from: `second.txt` by the
# second rule, and `more.txt` by it too, with what this file adds.
more.txt: extra.txt
%: %.gen
	mkdir -p $(dir $@) && cat $< > $@
%: %.raw
	cat $< > $@

# `kept.mid` could be made by the rule for `%` alone, so there is no rule for
# `kept.out`, which stands, and `chosen.out` is made by the rule after.
%.out: %.mid
	cat $< > $@
%.out: %.src
	cat $< > $@
