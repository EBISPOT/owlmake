OWN = all
export TWO = two
all: q.t r.t s.t w.t h.u p.v
q.t: OWN = mine
r.t: OWN += and $@
s.t: extra
w.t: OWN = later
h%: HERS = hers
p.v: export TWO = other
%.t: %.no
	echo "no $* $(OWN)" > $@
%.t: %.in
	echo "in $* $(OWN) $^" > $@
%.t:
	echo "any $* $(OWN)" > $@
%.u: %.no
	echo "no $* $(HERS)" > $@
%.u: %.in
	echo "in $* $(HERS)" > $@
%.v: %.no
	echo "no $* $$TWO" > $@
%.v: %.in
	echo "in $* $$TWO $(TWO)" > $@
n.out: OWN = mine
n.out: n.m
	cp $< $@
%.m: %.a
	echo "first $*" > $@
%.m: %.b
	echo "second $* $(OWN)" > $@
