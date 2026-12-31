# The module of `c` is cut from the mirrors of `b` and `c` in one. What it needs is made in the
# order the rules name it, so the mirror of `b`, which cannot be made, ends the build before that
# of `c` is made. Under `-k` that one is made all the same.
IMPORTS = b c

out.txt:
	$(MAKE) imports/c_import.owl || echo failed >> runs.txt
	$(MAKE) -k imports/c_import.owl || echo failed again >> runs.txt
	echo up > up/b.ofn
	$(MAKE) imports/c_import.owl
	cat runs.txt imports/c_import.owl > $@

imports/%_import.owl: mirror/merged.owl
	cp $< $@
	echo made $@ >> runs.txt
mirror/merged.owl: mirror/b.owl mirror/c.owl
	cat $^ > $@
	echo made $@ >> runs.txt
mirror/b.owl: up/b.ofn
	cp $< $@
	echo made $@ >> runs.txt
mirror/c.owl: up/c.ofn
	cp $< $@
	echo made $@ >> runs.txt
