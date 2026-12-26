# Only `imports/a_import.owl` is the import module of `a` and only `mirror/a.owl` is
# its mirror. A file of either name in another folder is a target of its own.
ONT = x
IMPORTS = a
all: x.owl
x.owl: x-edit.ofn
	cp $< $@
imports/%_import.owl: mirror/%.owl
	mkdir -p imports && sed s/one/module/ $< > $@
other/imports/%_import.owl: mirror/%.owl
	sed s/one/twin/ $< > $@
mirror/a.owl: a.ofn
	mkdir -p mirror && cp $< $@
components/a.owl: a.ofn
	sed s/one/component/ $< > $@
other/mirror/a.owl: a.ofn
	sed s/one/othermirror/ $< > $@
a.owl: a.ofn
	sed s/one/plain/ $< > $@
other/x.owl: a.ofn
	sed s/one/otherx/ $< > $@
other/imports/a_terms.txt: a.ofn
	echo terms > $@
reports/a_import.owl: a.ofn
	mkdir -p reports && sed s/one/report/ $< > $@
