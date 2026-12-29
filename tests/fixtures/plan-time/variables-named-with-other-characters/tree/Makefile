# A command line and an environment give a value to variables whose names hold a comma, a
# `%`, a `/` and a dot at the start.
a,b ?= one
.a = two
a%b ?= three
a/b.c,d = $(a,b) and $(.a) # each

ifeq ($(a,b),one)
WHICH = the one
else
WHICH = another
endif

out.txt: x.p
	cat $< > $@
	echo "[$(a,b)] [$(.a)] [$(a%b)] [$(a/b.c,d)] [$(.unset)] [$(un,set)] $(WHICH)" >> $@

%.p:
	echo "$* $(a%b) $(a,b)" > $@
