IMPORTS = hp

out.txt: mirror/data.txt hp.txt patterns.txt
	cat mirror/data.txt hp.txt patterns.txt > $@

mirror/data.txt: data.txt
	mkdir -p mirror && cp $< $@

hp.txt: mirror/hp.owl
	cp $< $@

mirror/hp.owl: hp-source.owl
	mkdir -p mirror && cp $< $@

patterns.txt: data.txt
	cp $< $@
