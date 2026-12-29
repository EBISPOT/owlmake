# A default marked `private` hides a value the run gives from every target, the one it is for
# too. A target that a line for a pattern gives the variable has that one, or the run's
# where its command line gives it.
out.txt: own.one other.one own.two other.two none.txt
	cat $^ > $@

%.one: V = pattern
own.one: private V ?= own
own.two: private W ?= own

%.one:
	echo "$@ [$(V)][$$V]" > $@
%.two:
	echo "$@ [$(W)][$$W]" > $@
none.txt:
	echo "$@ [$(V)][$$V] [$(W)][$$W]" > $@
