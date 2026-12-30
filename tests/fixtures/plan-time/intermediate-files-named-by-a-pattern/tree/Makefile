# The line names every file that a `.x` gives a `.y`, those that come after a plan is written
# among them, so `f.y` goes though a rule names it.
out.txt: f.t g.t
	cat f.t g.t > $@

.INTERMEDIATE: $(patsubst %.x,%.y,$(wildcard *.x))
f.t: f.y
g.t: g.y h.y
%.t:
	cat $^ > $@
%.y: %.x
	cat $< > $@
h.y: h.in
	cat $< > $@
