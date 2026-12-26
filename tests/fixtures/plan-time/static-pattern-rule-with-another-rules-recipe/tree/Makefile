# What the `%` of a static pattern rule stands for is said of the target, so `$*` is
# that text in the recipe any of its rules has.
out.txt: ab.out cd.out d/e.out f.out
	cat $^ > $@

ab.out: %.out: %.in
ab.out: added.txt
	echo "[$*] $< $^" > $@

# Of several, the last one says it.
cd.out: %.out: %.in
	echo "[$*] $< $^" > $@
cd.out: c%.out: %.two

d/e.out: d/%.out: %.in
	false
d/e.out:
	echo "[$*] [$(*F)] $< $^" > $@

# A pattern rule that has the recipe says what its own `%` stands for.
f.out: f.%: more.%
%.out: %.in
	echo "[$*] $< $^" > $@
