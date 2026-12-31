# A pattern fits `none.b`, and there is no `none.a` to make it of, so nothing makes it. A line says
# that it is on the way, so the target, the mirror and the module that need it stand while they are
# up to date with what else they are made from. Each fails for want of it once it is to be made
# again, and what else it needs is made by then.
IMPORTS = z

out.txt:
	echo there > g.b
	echo old > f.c
	echo old > mirror/z.owl
	echo old > imports/z_import.owl
	touch -d '3 hours ago' up.txt g.b
	touch -d '2 hours ago' f.c mirror/z.owl
	touch -d '1 hour ago' imports/z_import.owl
	$(MAKE) f.c
	$(MAKE) mirror/z.owl
	$(MAKE) imports/z_import.owl
	echo all stand >> runs.txt
	touch up.txt
	$(MAKE) f.c || echo no f.c >> runs.txt
	touch -d '3 hours ago' g.b
	$(MAKE) imports/z_import.owl || echo no module >> runs.txt
	touch none.a
	$(MAKE) f.c imports/z_import.owl
	cat runs.txt f.c mirror/z.owl imports/z_import.owl > $@

f.c: none.b g.b
	cat $^ > $@
	echo $@ >> runs.txt
mirror/z.owl: none.b g.b
	cat $^ > $@
	echo $@ >> runs.txt
imports/z_import.owl: mirror/z.owl
	cp $< $@
	echo $@ >> runs.txt
g.b: up.txt
	cp $< $@
	echo $@ >> runs.txt
%.b: %.a
	cp $< $@
	echo $@ >> runs.txt

.INTERMEDIATE: none.b
