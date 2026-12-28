X = false

# The switch decides what `NAME` is, and `NAME` which file is read.
ifeq ($(X),true)
NAME = in
else
NAME = out
endif

out.txt: $(NAME)-side.txt
	cat $< > $@

# Only the half the plan is not written under asks its caller for `EXTRA`.
ifeq ($(X),true)
ifeq ($(EXTRA),long)
extra.txt:
	echo with > $@
else
extra.txt:
	echo without > $@
endif
endif
