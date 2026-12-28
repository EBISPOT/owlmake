# The value the run gives the switch has other pattern rules than the plan is written with,
# or the same in another order: the first that value has and that can make a name makes it.
X = true
all: q.t h.u b.v q.k h.k own.t

# The one in the middle is there under `true` alone.
%.t: %.no
	echo "no $*" > $@
ifeq ($(X),true)
%.t: %.in
	echo "in $*" > $@
endif
%.t:
	echo "any $*" > $@
own.t: extra

# Behind the rule that needs nothing, the other is never come to.
ifeq ($(X),true)
%.u: %.no
	echo "no $*" > $@
endif
%.u:
	echo "any $*" > $@
ifneq ($(X),true)
%.u: %.no
	echo "no $*" > $@
endif

# Both can make `b.v`.
ifeq ($(X),true)
%.v: %.no
	echo "no $*" > $@
%.v: %.in
	echo "in $*" > $@
else
%.v: %.in
	echo "in $*" > $@
%.v: %.no
	echo "no $*" > $@
endif

# Two are there under `false` alone.
ifneq ($(X),true)
%.k: %.no
	echo "no $*" > $@
%.k: %.in
	echo "in $*" > $@
endif
%.k:
	echo "any $*" > $@
