# `g.b` has a rule of its own, and a line says that it is on the way. There already, it is made
# again where it is older than `g.a`, like any other file, with what is made from it. `g.c` and
# `f.d` are made by pattern rules, and one of those that is not there is asked for only with what
# needs it.
h.e: g.c g.d f.d
	cat $^ > $@
	echo $@ >> runs.txt

out.txt:
	echo old > g.b
	echo old > g.d
	echo old > f.b
	echo old > f.d
	echo old > h.e
	touch -d '4 hours ago' g.b
	touch -d '3 hours ago' g.a f.b
	touch -d '2 hours ago' g.d f.d
	touch -d '1 hour ago' h.e
	$(MAKE) h.e
	echo again >> runs.txt
	$(MAKE) h.e
	touch -d '1 minute ago' f.b
	touch -d '2 minutes ago' h.e
	$(MAKE) h.e
	ls *.a *.b *.c *.d *.e >> runs.txt || true
	cat runs.txt h.e > $@

%.c: %.b
	cp $< $@
	echo $@ >> runs.txt
%.d: %.c
	cp $< $@
	echo $@ >> runs.txt
g.b: g.a
	cp $< $@
	echo $@ >> runs.txt

.INTERMEDIATE: g.c g.b f.d
