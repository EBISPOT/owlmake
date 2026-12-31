# A run that names no target makes the first one there is, which is a mirror here: that one, and
# no module cut from it.
IMPORTS = b

mirror/b.owl: up/b.ofn
	cp $< $@
	echo made $@ >> runs.txt

imports/%_import.owl: mirror/%.owl
	cp $< $@
	echo made $@ >> runs.txt
