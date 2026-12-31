# No rule makes `f.b`, and a line says that it is on the way. What needs it stands while it is up
# to date with what else it is made from. Once it is to be made again, the build fails for want of
# the file. A run whose switch takes the line away asks for the file at once.
KEEP = true

f.d: f.c
	cp f.c $@
f.c: f.b f.a
	cp f.a $@

out.txt:
	echo old > f.c
	echo old > f.d
	touch -d '3 hours ago' f.a
	touch -d '2 hours ago' f.c
	touch -d '1 hour ago' f.d
	$(MAKE) f.c && echo stands >> runs.txt
	$(MAKE) f.d && echo stands >> runs.txt
	$(MAKE) f.b || echo no rule >> runs.txt
	$(MAKE) KEEP=false f.c || echo failed >> runs.txt
	touch f.a
	$(MAKE) f.d || echo failed >> runs.txt
	$(MAKE) -B f.c || echo failed >> runs.txt
	cat runs.txt f.c f.d > $@

ifeq ($(KEEP),true)
.INTERMEDIATE: f.b
endif
