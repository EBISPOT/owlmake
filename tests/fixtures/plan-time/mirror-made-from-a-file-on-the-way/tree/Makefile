# `up/b.mid` is on the way to the mirror and goes when the build is done. While the mirror is
# newer than `up/b.txt`, nothing makes the file again for its own sake.
IMPORTS = b

out.txt:
	$(MAKE) mirror/b.owl
	$(MAKE) all
	echo again >> runs.txt
	$(MAKE) all
	touch -d '1 hour ago' mirror/b.owl
	touch -d '1 minute ago' imports/b_import.owl
	echo more >> up/b.txt
	$(MAKE) all
	ls up >> runs.txt
	cat runs.txt imports/b_import.owl > $@

all: imports/b_import.owl

mirror/%.owl: up/%.mid
	cp $< $@
	echo made $@ >> runs.txt
up/%.mid: up/%.txt
	cp $< $@
	echo made $@ >> runs.txt

imports/%_import.owl: mirror/%.owl
	cp $< $@
	echo made $@ >> runs.txt
