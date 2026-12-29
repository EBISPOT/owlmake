IMPORTS = hp

out.txt: mirror/hp.owl
	cp $< $@

mirror/hp.owl: src/hp-source.owl src/header.txt
	mkdir -p mirror && cat $^ > $@
