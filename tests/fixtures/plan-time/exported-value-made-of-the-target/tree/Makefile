export MAKES = $@ from $<, $(@F) in $(@D)
export FIRST = $(shell head -n 1 $<)
export NAME = every target

all: out.txt sub/deep.txt one.seen own.txt kept.txt sums.txt
	echo "[$$MAKES]" > $@

out.txt: in.txt
	echo "[$$MAKES] [$$FIRST] [$$NAME]" > $@
	sh -c 'echo "$$MAKES"' >> $@

sub/deep.txt: other.txt
	mkdir -p sub
	echo "[$$MAKES] [$$FIRST]" > $@

%.seen: %.txt
	echo "[$$MAKES] [$$FIRST] [$$NAME]" > $@

# A line gives a target its own value of a variable the build exports, adds to it,
# keeps it from the command line, and exports one to a single target.
own.txt: NAME = this one
own.txt: in.txt
	echo "[$$NAME]" > $@

kept.txt: override NAME += and more
kept.txt: export ALONE = here
kept.txt: in.txt
	echo "[$$NAME] [$$ALONE]" > $@

sums.txt: NAME = handed on
sums.txt: in.txt
	$(MAKE) inner.txt
	cp inner.txt $@

inner.txt: in.txt
	echo "[$$NAME] [$$ALONE]" > $@
