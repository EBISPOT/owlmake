# Which pattern rules there are, and in which order, is decided by two switches together.
X = true
Y = false
all: b.t q.u.src t.k

# Under the values of the run: `%.in`, then `%.no`, then the one that needs nothing.
ifeq ($(X),true)
%.t: %.no
	echo "no $*" > $@
%.t: %.in
	echo "in $*" > $@
else
%.t: %.in
	echo "in $*" > $@
ifeq ($(Y),true)
%.t: %.no
	echo "no $* too" > $@
endif
endif
ifeq ($(Y),true)
%.t:
	echo "any $*" > $@
endif

# The first rule is there under either value of `X` while `Y` is off: the second is the
# same one given again, and takes its place.
ifneq ($(X),true)
%.k: %.src
	echo "first $*" > $@
endif
ifneq ($(Y),true)
%.k: %.src
	echo "again $*" > $@
endif
%.k:
	echo "any $*" > $@

# The second file is made by a rule that `Y` takes away, so another one makes the first.
%.u: %.mid
	echo "mid $*" > $@
ifneq ($(Y),true)
%.mid: %.src
	cp $< $@
endif
%.u:
	echo "any $*" > $@
%.u.src: %.u
	cp $< $@
