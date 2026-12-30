# The options by which a recipe tells a make how to report are in the `MAKEFLAGS` of what the
# recipes of that make start, wherever on the line they stand, and in that of the makes below.
out.txt:
	MAKEFLAGS= $(MAKE) -s a.txt
	MAKEFLAGS= $(MAKE) b.txt --no-print-directory V=1
	MAKEFLAGS= $(MAKE) -sk c.txt
	MAKEFLAGS= $(MAKE) -l 4 -Oline d.txt
	MAKEFLAGS= $(MAKE) e.txt -w -B
	MAKEFLAGS= $(MAKE) f.txt
	cat a.txt b.txt c.txt d.txt e.txt f.txt > $@

%.txt: %.in
	echo "$@ [$$MAKEFLAGS][$$MFLAGS]" > $@
	$(MAKE) $*.next
	cat $*.next >> $@

%.next: %.in
	echo "$@ [$$MAKEFLAGS][$$MFLAGS]" > $@
