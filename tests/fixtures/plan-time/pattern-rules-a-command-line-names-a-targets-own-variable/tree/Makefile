OWN = all
all: q.t h.t r.t
q.t: OWN = mine
r.t: OWN += more
%.t: %.no
	echo "no $* $(OWN)" > $@
%.t: %.in
	echo "in $* $(OWN) $^" > $@
