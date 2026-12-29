# Of the files on the way to out.txt, `one.y` stays for being one a pattern says, and `one.x`
# for being one a pattern names among prerequisites. `one.v` stays where IMP is on, since a
# line names it there. The other line inside the conditional keeps nothing more.
IMP = true

out.txt: one.z
	cp $< $@

.SECONDARY: $(patsubst %.w,%.y,$(wildcard *.w))

listed.txt: $(patsubst %.w,%.x,$(wildcard *.w))
	cat $^ > $@

ifeq ($(IMP),true)
named.txt: one.v
	cp $< $@

.PRECIOUS: one.y
endif

%.z: %.v
	cp $< $@

%.v: %.y
	cp $< $@

%.y: %.x
	cp $< $@

%.x: %.w
	cp $< $@
