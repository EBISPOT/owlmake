# Pattern rules make the `.g` files on the way to the `.d` files, which only a run names. Those
# that a line says are kept stay, though no rule names them. `four.g` goes.
out.txt: one.c
	cp $< $@

.SECONDARY: one.g deep.h
.PRECIOUS: two.g
.NOTINTERMEDIATE: three.g

%.c: %.a
	cp $< $@

%.d: %.g
	sed 's/^/d of /' $< > $@

%.g: %.h
	sed 's/^/g of /' $< > $@

%.h: %.a
	sed 's/^/h of /' $< > $@
