# `one` is only on the way to `out.txt`, so it is made once `two` is, whose recipe leaves the
# file that it reads. So is `f.c`, which a pattern rule makes and whose name nothing gives.
out.txt: one two
	cat $^ > $@

.INTERMEDIATE: one
one: f.a
	cat list.txt > $@

two: f.a
	echo made > list.txt
	cp $< $@

%.d: %.c three
	cat $^ > $@

%.c: %.a
	cat other.txt > $@

three: f.a
	echo other > other.txt
	cp $< $@
