out.txt: some.one
	$(MAKE) own.one below.one V=given
	cat some.one own.one below.one > $@

# What a line for a pattern adds to a variable a command line gives is the run's value once
# more, for this target and for each above it that the pattern fits: no plan says how often.
%.one: V += pattern

# A line of the target's own gives it the run's value, once.
own.one: V += own
below.one: V = below
%.one:
	echo "$@ [$(V)][$$V]" > $@
