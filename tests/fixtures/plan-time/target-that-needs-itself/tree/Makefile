# A target that needs itself is made without: it is no part of what its recipe
# reads, though it is where the rule makes any other name.
all: a.part b.part explicit.txt listed.txt chosen.whole

%.part: a.part seed.txt
	echo "$@ from [$^] [$<] [$|]" > $@
explicit.txt: explicit.txt seed.txt | explicit.txt
	echo "$@ from [$^] [$<] [$|]" > $@
listed.txt: seed.txt | listed.txt a.part
	echo "$@ from [$^] [$<] [$|]" > $@

# Nothing names `q.way`, so nothing makes it, and `chosen.way` cannot be made from it:
# the second rule for `%.whole` makes `chosen.whole`.
%.whole: %.way
	echo "$@ from [$^]" > $@
%.way: q.way
	echo "$@ from [$^]" > $@
%.whole: %.mid
	echo "$@ from [$^]" > $@
%.mid: %.src
	echo "$@ from [$^]" > $@

# Asked for on the command line, and named nowhere else.
%.later: asked.later seed.txt
	echo "$@ after `cat seed.txt`" > $@
