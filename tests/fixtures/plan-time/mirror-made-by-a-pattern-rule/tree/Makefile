IMPORTS = hp

out.txt: mirror/hp.owl
	cp $< $@

mirror/%.owl: sources/%.ofn sources/header.txt
	mkdir -p mirror && cat sources/header.txt $< > $@ && echo "# $* from $^" >> $@
