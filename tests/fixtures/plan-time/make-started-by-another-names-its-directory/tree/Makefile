# A make another starts names the directory it works in (`w`), but where it is told to be
# silent or to name none. What its recipes start is told so, and so are the makes below.
out.txt:
	MAKEFLAGS= $(MAKE) a.txt
	MAKEFLAGS=k $(MAKE) b.txt V=1
	MAKEFLAGS=s $(MAKE) c.txt
	MAKEFLAGS=' --no-print-directory' $(MAKE) d.txt
	MAKEFLAGS= MAKELEVEL= $(MAKE) e.txt
	cat a.txt b.txt c.txt d.txt e.txt > $@

%.txt: %.in
	echo "$@ [$$MAKEFLAGS][$$MFLAGS]" > $@
	$(MAKE) $*.next
	cat $*.next >> $@

%.next: %.in
	echo "$@ [$$MAKEFLAGS][$$MFLAGS]" > $@
