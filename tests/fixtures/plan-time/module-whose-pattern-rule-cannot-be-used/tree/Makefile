# A pattern rule makes the modules, and one of the files it needs is not there. There is no
# rule for that module then: it is read as it stands, and nothing fetches its mirror. The
# other one has all its rule needs.
IMPORTS = a b

out.txt: imports/a_import.owl imports/b_import.owl
	cat $^ > $@

imports/%_import.owl: mirror/%.owl imports/%_terms.txt
	cat $^ > $@

mirror/%.owl: %.ofn
	mkdir -p mirror
	cp $< $@
	echo mirror of $* >> runs.txt
