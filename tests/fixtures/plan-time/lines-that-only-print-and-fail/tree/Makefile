# A line that only prints stops its recipe where it fails, as any other line does, and
# says which way an `&&` or an `||` after it goes.
all:
	-$(MAKE) -k number.txt format.txt options.txt operands.txt and.txt or.txt ignored.txt parted.txt nested.txt

number.txt:
	printf '%d\n' abc
	touch $@

format.txt:
	printf '100%\n'
	touch $@

options.txt:
	ls --nosuch
	touch $@

operands.txt:
	date +%Y +%m
	touch $@

and.txt:
	printf '%d\n' abc && echo after > $@

or.txt:
	printf '%d\n' abc || echo instead > $@

ignored.txt:
	-printf '%d\n' abc
	echo ignored > $@

parted.txt:
	printf '%d\n' abc; echo parted > $@

nested.txt:
	printf '%s\n' "$$(echo from the shell > side.txt)"
	echo nested > $@
