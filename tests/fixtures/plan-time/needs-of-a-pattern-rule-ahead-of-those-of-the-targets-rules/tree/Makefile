# A pattern rule gives `b.x`, `c.x` and `d.x` a recipe, and rules of their own give them more
# to need: `::` rules, one of them with no recipe, and rules with a single colon. What the
# pattern rule needs is made first, `s1` that it only waits for among it, and then what the
# others name in their order. `d.x` needs `s1` itself, too, and is made again when it is newer.
out.txt: b.x c.x d.x
	touch -d '2001-01-01' b.a b.x c.a c.x d.a d.x s2 s3 s4
	$(MAKE) c.x d.x
	cat runs.txt > $@

b.x:: s2
b.x:: s3
	echo "own $@ of $^" >> runs.txt
	touch $@
c.x: s4 | s5
c.x: s3
d.x: s1

%.x: %.a | s1
	echo "pattern $@ of $<" >> runs.txt
	touch $@

b.a c.a d.a s1 s2 s3 s4 s5:
	echo "$@" >> runs.txt
	touch $@
