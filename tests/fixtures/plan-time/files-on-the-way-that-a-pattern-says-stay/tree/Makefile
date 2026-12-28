# Each `.g` file made from an `.a` file there is stays. A `.h` file goes.
out.txt: one.a
	cp $< $@

.SECONDARY: $(patsubst %.a,%.g,$(wildcard *.a))

%.d: %.g %.h
	cat $^ > $@

%.g: %.a
	cp $< $@

%.h: %.a
	cp $< $@
