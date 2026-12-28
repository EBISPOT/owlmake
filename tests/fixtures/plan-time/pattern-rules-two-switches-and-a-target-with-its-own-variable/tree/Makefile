X = true
Y = false
all: q.t h.t s.t
ifeq ($(Y),true)
q.t: OWN = mine
s.t: extra
else
q.t: OWN = else
endif
%.t: %.no
	echo "no $* $(OWN)" > $@
ifeq ($(X),true)
%.t: %.in
	echo "in $* $(OWN)" > $@
else
%.t:
	echo "any $* $(OWN) $^" > $@
endif
