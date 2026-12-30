# What a build makes that names no target is decided by a switch for one value of X, and is
# one thing for every other.
MIR = true
ifeq ($(X),a)
ifeq ($(MIR),true)
first: one.txt
else
second: two.txt
endif
endif

rest: three.txt

%.txt:
	echo $@ "$(X)" > $@
.PRECIOUS: %.txt
