out.txt: sub/two-y.txt
	cat $^ > $@

# Expanded again for the name: a folder is put in front of what `%` gives, and
# `$*` has it already.
.SECONDEXPANSION:
LAST = one
two-%.txt: %-$$(LAST) $$*-two
	echo "$^" > $@
sub/y-one sub/y-two:
	echo made > $@
