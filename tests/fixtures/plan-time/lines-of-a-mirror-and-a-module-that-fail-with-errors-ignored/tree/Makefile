# Under `-i` the lines of a mirror's recipe and of a module's go on past one that fails, as those
# of any recipe do. Without it the build ends there.
IMPORTS = b

out.txt:
	$(MAKE) all || echo failed >> runs.txt
	$(MAKE) -k all || echo failed again >> runs.txt
	$(MAKE) -i all
	cat runs.txt imports/b_import.owl > $@

all: imports/b_import.owl

mirror/b.owl: up/b.ofn
	false
	cp $< $@
	false && echo not said >> runs.txt
	echo made $@ >> runs.txt

imports/%_import.owl: mirror/%.owl
	test -f no-such-file
	cp $< $@
	echo made $@ >> runs.txt
