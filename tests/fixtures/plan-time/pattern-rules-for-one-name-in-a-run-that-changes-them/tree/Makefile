# Each of the rules for one name is another under the value that the run gives the switch, and
# each keeps its place: the first that has what it needs makes the name.
IMP = true
ifeq ($(IMP),true)
V = data
%.t: %.no
	echo "no $*" > $@
%.t:
	echo "$* data" > $@
else
V = more
%.t: %.no
	echo "not $*" > $@
%.t:
	echo "$* more" > $@
endif

# The one in the middle alone.
%.m: %.no
	echo "no $*" > $@
%.m: %.in
	echo "in $* $(V)" > $@
%.m:
	echo "$*" > $@

all: q.t h.t q.m h.m r.m
