# The mirrors of `y` and `z` are put in place from what `mirror-y` and `mirror-z` fetch, and
# those rules and the line that makes the two phony stand under BIG. With BIG off nothing
# makes the mirrors. `cut.txt` names that of `z`, so it and the module of `z` fail before
# their recipes run, and the module that is there is left as it is. Nothing names that of
# `y`, so no rule is for its module, which stands.
BIG = true
IMPORTS = a y z

out.txt:
	$(MAKE) BIG=false imports/y_import.owl || echo "nothing makes the mirror of y" >> runs.txt
	$(MAKE) BIG=false imports/z_import.owl || echo "nothing makes the mirror of z" >> runs.txt
	$(MAKE) BIG=false cut.txt || echo "nothing to cut from" >> runs.txt
	cat imports/y_import.owl imports/z_import.owl > $@
	ls *.txt mirror >> $@
	$(MAKE) all_imports cut.txt
	cat imports/y_import.owl imports/z_import.owl cut.txt runs.txt >> $@

all_imports: imports/a_import.owl imports/y_import.owl imports/z_import.owl

imports/%_import.owl: mirror/%.owl
	cat $< > $@
	echo "made $@" >> runs.txt
.PRECIOUS: imports/%_import.owl mirror/%.owl

cut.txt: mirror/z.owl
	cat $< > $@

mirror/a.owl: up/a.ofn
	cat $< > $@
	echo "made $@" >> runs.txt

ifeq ($(BIG),true)
.PHONY: mirror-y mirror-z
mirror-y: | tmp
	cat up/y.ofn > tmp/$@.owl
	echo "fetched y" >> runs.txt
mirror-z: | tmp
	cat up/z.ofn > tmp/$@.owl
	echo "fetched z" >> runs.txt
endif
mirror/%.owl: mirror-% | mirror
	if [ -f tmp/mirror-$*.owl ]; then if cmp -s tmp/mirror-$*.owl $@ ; then echo "Mirror identical, ignoring."; else echo "Mirrors different, updating." && cp tmp/mirror-$*.owl $@; fi; fi

tmp mirror:
	mkdir -p $@
