# A recipe reads the value a line of the target's own gives a variable, and its processes
# have the one that a line for a pattern exports. One that only adds to the variable
# exports the whole of it.
out.txt: a.one b.two c.three d.one
	cat $^ > $@

%.one: export V = pattern
a.one: V = own
%.two: export V += pattern
b.two: V = own
%.three: export V = pattern
c.three: export V = own

%.one %.two %.three:
	echo "$@ [$(V)][$$V]" > $@
