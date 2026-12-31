# Where `.SECONDARY:` names nothing, a file that a rule names is on the way to others though a
# pattern of `.PRECIOUS` fits it and it is there. Behind another on the way, `f.d` or `none.d`,
# it is made in its turn: `g.b` after `x.c`, and not at all where `none.c` before it cannot be
# had. For `none.d` itself it is a file like any other, and made again first.
.PHONY: all none
all: f.d
none: none.d

out.txt:
	echo old > g.b
	touch -d '1 hour ago' g.b
	$(MAKE) all
	touch -d '1 hour ago' g.b
	$(MAKE) none || echo no none >> runs.txt
	$(MAKE) none.d || echo no none.d >> runs.txt
	cat runs.txt f.d > $@

f.d: x.c g.b
	cat $^ > $@
	echo $@ >> runs.txt
none.d: none.c g.b
	cat $^ > $@
	echo $@ >> runs.txt
%.c: %.a
	cp $< $@
	echo $@ >> runs.txt
%.b: %.a
	cp $< $@
	echo $@ >> runs.txt

.SECONDARY:
.PRECIOUS: %.b
