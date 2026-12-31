# `&&` and `||` bind alike and group from the left: in `a && b || true` a failing `a`
# skips `b`, and the line goes on.
first-fails.txt:
	false && echo one > first-skipped.txt || true
	echo done > $@

# So where owlmake runs each command of the list itself.
file-commands.txt:
	cp missing.txt copied.txt && echo two > file-skipped.txt || true
	echo done > $@

part-way.txt:
	echo one > part-one.txt && mv missing.txt part-two.txt && echo three > part-three.txt || :
	echo done > $@

all-succeed.txt:
	echo one > all-one.txt && echo two > all-two.txt || true
	echo done > $@

# What `&&` joins on after the `|| true` runs, whatever failed before it.
goes-on.txt:
	false && echo one > on-one.txt || true && echo two > $@

# An `||` earlier in the list runs what follows it, and the list goes on from there.
or-first.txt:
	false || echo one > or-one.txt && cp missing.txt or-two.txt || true
	echo done > $@

or-skips.txt:
	true || echo one > skipped-one.txt || true
	echo done > $@

in-a-branch.txt:
	if [ -f Makefile ] || [ -f owlmake.yaml ]; then false && echo one > branch-one.txt || true; echo two > $@; fi

or-another-command.txt:
	false && echo one > another-one.txt || echo two > $@
