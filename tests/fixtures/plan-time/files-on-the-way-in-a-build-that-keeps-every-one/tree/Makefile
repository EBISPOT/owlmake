# `.SECONDARY:` with no name keeps every file on the way, `g.b` among them, which a line calls
# intermediate. One that is not there is not made for its own sake: nothing is made again for want
# of it, and where it is made all the same, it stays.
.PHONY: all
all: f.c g.c

out.txt:
	echo there > g.b
	touch -d '1 hour ago' g.b
	$(MAKE) all
	echo again >> runs.txt
	rm f.b
	echo there > g.b
	touch -d '1 hour ago' g.c
	$(MAKE) all
	rm g.b
	touch g.a
	touch -d '1 hour ago' g.c
	$(MAKE) all
	ls *.a *.b *.c >> runs.txt
	cat runs.txt f.c g.c > $@

%.c: %.b
	cp $< $@
	echo $@ >> runs.txt
%.b: %.a
	cp $< $@
	echo $@ >> runs.txt

.INTERMEDIATE: g.b
.SECONDARY:
