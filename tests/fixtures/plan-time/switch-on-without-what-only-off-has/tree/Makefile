MIR = false

all: a.out

# With the switch on there is no rule for `a.out`, which only the `else` has
# a pattern rule for.
ifeq ($(MIR),true)
fetched.txt:
	echo fetched > $@
else
%.out: %.in
	cp $< $@
endif
