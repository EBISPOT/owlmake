# A default gives the goal nothing: it has a value from the start.
.DEFAULT_GOAL ?= a.txt
LAST = $(FIRST) c.txt
FIRST = b.txt
.DEFAULT_GOAL = $(lastword $(LAST))
a.txt:
	echo a > $@
b.txt:
	echo b > $@
c.txt:
	echo c > $@
FIRST = a.txt
c.txt: read.txt
read.txt:
	echo "the goal is $(.DEFAULT_GOAL)" > $@
