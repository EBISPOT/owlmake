IMPORTS = hp

out.txt: mirror/hp.owl
	cp $< $@

mirror/hp.owl: hp-source.owl
	mkdir -p mirror && cp $< $@
