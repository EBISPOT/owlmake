PATTERN = *.txt

.PHONY: all
all: a.md b.md c.md d.md e.md f.md g.md h.md i.md

a.md:
	if [ *.txt = one.txt ]; then echo one > $@; else echo not one > $@; fi
b.md:
	if [ one.txt != on?.txt ]; then echo another > $@; else echo the same > $@; fi
c.md:
	if [ -f *.txt ]; then echo a file > $@; else echo no file > $@; fi
d.md:
	if [ -s new*.csv ]; then echo filled > $@; else echo empty > $@; fi
e.md:
	if [ ! -f *.none ]; then echo none > $@; else echo some > $@; fi
f.md:
	if [ "*.txt" = one.txt ]; then echo quoted > $@; else echo its text > $@; fi
g.md:
	if [ -f $(PATTERN) ]; then echo a file > $@; else echo no file > $@; fi
h.md:
	if [ -d di[r] ]; then echo a folder > $@; else echo no folder > $@; fi
i.md:
	[ new*.csv = new.csv ] && echo came > $@ || echo is not there > $@
